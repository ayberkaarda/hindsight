//! Who wrote this value?

use std::ops::Range;

use hs_query::{Answer, Cancel, Timeline, Watch, frames};
use hs_symbols::{Doubt, Owner, Place, Variable};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::calls::calls;
use crate::view::{JumpView, PlaceView, Reached};
use crate::{Session, SessionError};

/// What a question is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[ts(export)]
pub enum Subject {
    /// A variable or a part of it, like `list[2].name`
    Variable {
        /// Number of the function in [`crate::StateView::frames`]
        frame: usize,
        /// The path
        path: String,
    },
    /// Bytes in the first memory
    Memory {
        /// First byte
        start: u32,
        /// Number of bytes
        length: u32,
    },
    /// A parameter or local of the module
    Local {
        /// Number of the function in [`crate::StateView::frames`]
        frame: usize,
        /// Number of the local
        index: u16,
    },
    /// A global of the module
    Global {
        /// Number of the global
        index: u32,
    },
}

/// Where a search goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Direction {
    /// To the last write before the tick
    Back,
    /// To the first write from the tick on
    Forward,
}

/// The place of a variable at the tick of a question.
struct Asked {
    path: String,
    /// Position of the function on the stack
    frame: u32,
    place: Option<Place>,
    valid: Option<Range<u32>>,
    listed: bool,
    unset: bool,
    owner: Owner,
}

impl Session {
    /// A variable or a part of it at a tick.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if there is no such variable.
    pub fn variable(
        &self,
        timeline: &mut Timeline<'_>,
        tick: u64,
        frame: usize,
        path: &str,
        cancel: &Cancel,
    ) -> Result<Variable, SessionError> {
        let symbols = self.need_symbols()?;
        let program = &timeline.seek(tick, cancel)?.program;
        let found = self.with_call(program, frame, |call, scene| {
            symbols.follow(path, scene.address().unwrap_or_default(), call.frame.as_ref(), scene)
        })?;
        Ok(found?)
    }

    /// Finds the write that gave a place its value at a tick, or the next one.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if the place is not certain or the write that
    /// was found belongs to something else. The answer is never a guess.
    pub fn ask(
        &self,
        timeline: &mut Timeline<'_>,
        subject: &Subject,
        direction: Direction,
        tick: u64,
        cancel: &Cancel,
    ) -> Result<JumpView, SessionError> {
        let (watch, asked) = self.watch(timeline, subject, tick, cancel)?;
        let answer = match direction {
            Direction::Back => timeline.last(&watch, tick, cancel)?,
            Direction::Forward => timeline.first(&watch, tick, cancel)?,
        };
        if let Some((asked, found)) = asked.zip(answer.tick) {
            self.belongs(timeline, asked, direction, (tick, found), cancel)?;
        }
        let place = match watch {
            Watch::Memory { memory: 0, start, length } => Some(PlaceView { start, length }),
            _ => None,
        };
        Ok(JumpView { place, ..answer.into() })
    }

    /// The bytes that belong to a value and to nothing else at a tick.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if that is not certain or the value is not in
    /// the memory.
    pub fn bytes_of(
        &self,
        timeline: &mut Timeline<'_>,
        subject: &Subject,
        tick: u64,
        cancel: &Cancel,
    ) -> Result<PlaceView, SessionError> {
        match self.watch(timeline, subject, tick, cancel)?.0 {
            Watch::Memory { memory: 0, start, length } => Ok(PlaceView { start, length }),
            _ => Err(SessionError::NotInMemory),
        }
    }

    fn watch(
        &self,
        timeline: &mut Timeline<'_>,
        subject: &Subject,
        tick: u64,
        cancel: &Cancel,
    ) -> Result<(Watch, Option<Asked>), SessionError> {
        let (frame, path) = match subject {
            Subject::Memory { start, length } => {
                return Ok((Watch::Memory { memory: 0, start: *start, length: *length }, None));
            }
            Subject::Global { index } => return Ok((Watch::Global(*index), None)),
            Subject::Local { frame, index } => {
                let program = &timeline.seek(tick, cancel)?.program;
                let watch = self.with_call(program, *frame, |call, _| {
                    let parameter = *index < call.position.parameters;
                    let exists = usize::from(*index) < call.position.locals.len();
                    exists.then_some(Watch::Local { frame: call.index as u32, index: *index, parameter })
                })?;
                return Ok((watch.ok_or(SessionError::NoFrame(tick))?, None));
            }
            Subject::Variable { frame, path } => (*frame, path),
        };
        let found = self.variable(timeline, tick, frame, path, cancel)?;
        if found.doubt == Some(Doubt::Reused) {
            return Err(SessionError::Uncertain { path: path.clone(), tick });
        }
        if let (true, Some(Place::Memory { address, length })) = (found.shared, found.place) {
            return Err(SessionError::Shared { path: path.clone(), address, length });
        }
        let program = &timeline.seek(tick, cancel)?.program;
        let (watch, index) = self.with_call(program, frame, |call, scene| {
            let index = call.index as u32;
            (found.place.and_then(|place| scene.watch(place, index)), index)
        })?;
        let watch = watch.ok_or_else(|| SessionError::NoPlace { path: path.clone(), tick })?;
        let asked = Asked {
            path: path.clone(),
            frame: index,
            place: found.place,
            valid: found.valid,
            listed: found.listed,
            unset: found.doubt == Some(Doubt::Unset),
            owner: found.owner,
        };
        Ok((watch, Some(asked)))
    }

    /// Refuses a write to the place of a variable while the place belonged to
    /// something else.
    fn belongs(
        &self,
        timeline: &mut Timeline<'_>,
        asked: Asked,
        direction: Direction,
        (tick, found): (u64, u64),
        cancel: &Cancel,
    ) -> Result<(), SessionError> {
        let valid = asked.valid.as_ref();
        match (asked.owner, direction) {
            (Owner::Program, _) => Ok(()),
            // The state in which the write is executed still belongs to the
            // variable. With optimisation the next variable can begin with
            // this write, so the place must be certain again after it.
            (_, Direction::Forward) => {
                let left = timeline.is_left(asked.frame, valid, tick..found + 1, cancel)?
                    || (asked.listed && self.place(timeline, &asked, found + 1, cancel)? != asked.place);
                if left { Err(SessionError::NotWrittenAgain { path: asked.path, found }) } else { Ok(()) }
            }
            // The value comes from before the call.
            (Owner::Caller, Direction::Back) => Ok(()),
            (Owner::Call, Direction::Back) => {
                // A variable with a value has it from the last write, also if
                // that was before its block. One without a value shows the
                // bytes of another one.
                let valid = valid.filter(|_| asked.unset);
                let left = timeline.is_left(asked.frame, valid, found + 1..tick, cancel)?;
                if left { Err(SessionError::NotWritten { path: asked.path, found }) } else { Ok(()) }
            }
        }
    }

    /// The place of a variable at another tick, if the function still has it
    /// for certain.
    fn place(
        &self,
        timeline: &mut Timeline<'_>,
        asked: &Asked,
        tick: u64,
        cancel: &Cancel,
    ) -> Result<Option<Place>, SessionError> {
        let symbols = self.need_symbols()?;
        let program = &timeline.seek(tick, cancel)?.program;
        let positions = frames(program);
        let calls = calls(program.module(), Some(symbols), &positions);
        let mut calls = calls.iter().filter(|call| call.index == asked.frame as usize);
        Ok(calls.find_map(|call| {
            let scene = hs_query::Scene::new(program, call.position);
            let found = symbols.follow(&asked.path, scene.address()?, call.frame.as_ref(), &scene);
            found.ok().filter(|found| found.doubt != Some(Doubt::Reused))?.place
        }))
    }
}

pub(crate) fn jump(answer: Answer, otherwise: (Reached, Option<u64>)) -> JumpView {
    let (reached, tick) = match answer.tick {
        Some(tick) => (Reached::Found, Some(tick)),
        None => otherwise,
    };
    JumpView {
        tick,
        reached,
        place: None,
        replayed: answer.replayed.into_iter().map(|index| index as u32).collect(),
        skipped: answer.skipped as u32,
    }
}

impl From<Answer> for JumpView {
    fn from(answer: Answer) -> Self {
        jump(answer, (Reached::Nothing, None))
    }
}
