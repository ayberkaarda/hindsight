//! The functions that are being executed.

use std::ops::Range;

use hs_query::{Cancel, Position, Scene, Timeline, address, frames};
use hs_record::Program;
use hs_symbols::{Frame, Symbols};
use hs_vm::{Instr, Module, Op, Shape};

use crate::names::function;
use crate::view::{AccessView, FrameView, StateView};
use crate::{Session, SessionError};

/// Most functions in a [`StateView`].
const MOST_FRAMES: usize = 200;

/// A function of the source that is being executed.
#[derive(Debug)]
pub struct Call<'a> {
    /// The function of the module that contains it
    pub position: &'a Position,
    /// Position of that function on the stack; 0 is the outermost one
    pub index: usize,
    /// Nothing if there is no debug information about the function
    pub frame: Option<Frame>,
}

impl Call<'_> {
    /// Whether the code is part of the function that called it.
    #[must_use]
    pub fn is_inlined(&self) -> bool {
        self.frame.as_ref().is_some_and(|frame| frame.inlined)
    }
}

/// The functions that are being executed, innermost first, with the inlined
/// ones.
#[must_use]
pub fn calls<'a>(module: &Module, symbols: Option<&Symbols>, positions: &'a [Position]) -> Vec<Call<'a>> {
    some_calls(module, symbols, positions, usize::MAX)
}

fn some_calls<'a>(
    module: &Module,
    symbols: Option<&Symbols>,
    positions: &'a [Position],
    most: usize,
) -> Vec<Call<'a>> {
    let mut all = Vec::new();
    for (index, position) in positions.iter().enumerate().rev().take(most) {
        let frames = symbols.zip(address(module, position.pc));
        let frames = frames.map(|(symbols, address)| symbols.frames(address)).unwrap_or_default();
        if frames.is_empty() {
            all.push(Call { position, index, frame: None });
        }
        all.extend(frames.into_iter().map(|frame| Call { position, index, frame: Some(frame) }));
    }
    all
}

impl Session {
    /// The program at a tick.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if there is no such tick.
    pub fn state(
        &self,
        timeline: &mut Timeline<'_>,
        tick: u64,
        cancel: &Cancel,
    ) -> Result<StateView, SessionError> {
        let (frames, _) = self.stack(timeline, tick, 0..MOST_FRAMES, cancel)?;
        let program = &timeline.state().program;
        Ok(StateView { tick, frames, depth: program.machine.depth() as u32, access: access(program) })
    }

    /// A part of the functions that are being executed, innermost first, and
    /// the number of all of them. Until the outermost one is part of the
    /// answer there can be more, because inlined functions further out are not
    /// counted yet.
    ///
    /// # Errors
    ///
    /// Returns [`SessionError`] if there is no such tick.
    pub fn stack(
        &self,
        timeline: &mut Timeline<'_>,
        tick: u64,
        part: Range<usize>,
        cancel: &Cancel,
    ) -> Result<(Vec<FrameView>, usize), SessionError> {
        let program = &timeline.seek(tick, cancel)?.program;
        let module = program.module();
        let positions = frames(program);
        let calls = some_calls(module, self.symbols(), &positions, part.end);
        let shown = calls.iter().take(part.end).skip(part.start).map(|call| self.frame(module, call));
        Ok((shown.collect(), calls.len() + positions.len().saturating_sub(part.end)))
    }

    fn frame(&self, module: &Module, call: &Call<'_>) -> FrameView {
        let line = call.frame.as_ref().and_then(|frame| frame.line);
        let pc = call.position.pc;
        FrameView {
            function: match &call.frame {
                Some(frame) => frame.name.clone(),
                None => function(module, call.position.function),
            },
            inlined: call.is_inlined(),
            file: line.map(|line| line.file),
            line: line.map(|line| line.line).filter(|line| *line > 0),
            column: line.map_or(0, |line| line.column),
            offset: module.offset(pc).unwrap_or_default(),
            instruction: module.code().get(pc as usize).map(ToString::to_string).unwrap_or_default(),
        }
    }

    /// Finds a function that is being executed by its number in
    /// [`StateView::frames`] and passes it on.
    pub(crate) fn with_call<T>(
        &self,
        program: &Program,
        number: usize,
        then: impl FnOnce(&Call<'_>, &Scene<'_>) -> T,
    ) -> Result<T, SessionError> {
        let positions = frames(program);
        let calls = some_calls(program.module(), self.symbols(), &positions, number.saturating_add(1));
        let call = calls.get(number).ok_or(SessionError::NoFrame(program.machine.tick()))?;
        Ok(then(call, &Scene::new(program, call.position)))
    }
}

/// The bytes that the next instruction reads or writes.
fn access(program: &Program) -> Option<AccessView> {
    let machine = &program.machine;
    machine.frames().first()?;
    let Instr { op, d, a, b, imm } = *program.module().code().get(machine.pc() as usize)?;
    let slot =
        |slot: u16| machine.stack_slot(machine.base() + u32::from(slot)).map(|value| u64::from(value as u32));
    let view = |start, length, write| Some(AccessView { start, length, write });
    match (op, op.describe().0, op.access_width()) {
        (_, Shape::Load, Some(width)) => view(slot(a)? + u64::from(imm), width.into(), false),
        (_, Shape::Store, Some(width)) => view(slot(a)? + u64::from(imm), width.into(), true),
        (Op::MemoryCopy | Op::MemoryFill | Op::MemoryInit, ..) => view(slot(d)?, slot(b)?, true),
        _ => None,
    }
}
