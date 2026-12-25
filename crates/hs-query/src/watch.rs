//! What a search looks for.

use hs_record::{PAGE, Replay, Segment};
use hs_vm::{Module, Op, Probe, Step};

/// Something that happens at some instructions of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Watch {
    /// A byte of a range is written, by the program or by a function outside
    /// of it, also if the value stays the same.
    Memory {
        /// Address of the memory; 0 is the first one
        memory: u32,
        /// First byte
        start: u32,
        /// Number of bytes
        length: u32,
    },
    /// A global is set.
    Global(u32),
    /// A parameter or local of a function that is being executed is written.
    /// The call writes the parameters, and the first instruction of the
    /// function sets the other locals to zero.
    ///
    /// The frame must exist in the state where the search begins, and a local
    /// that is no parameter exists only after the first instruction of its
    /// function.
    Local {
        /// Position of the function in the list of called functions; 0 is the
        /// outermost one
        frame: u32,
        /// Number of the parameter or local
        index: u16,
        /// Whether it is a parameter
        parameter: bool,
    },
    /// One of these positions in the code is reached. Ascending.
    Code(Vec<u32>),
    /// One of these positions in the code is reached by a function that is
    /// being executed, or that function is left. A function that it calls does
    /// not count, even if it is the same one.
    Steps {
        /// Positions in the code. Ascending
        code: Vec<u32>,
        /// Position of the function in the list of called functions; 0 is the
        /// outermost one
        frame: u32,
    },
    /// At most so many functions are being executed.
    Depth(u32),
}

impl Watch {
    /// Whether the state itself can fulfil the condition, not an instruction.
    pub(crate) fn is_place(&self) -> bool {
        matches!(self, Self::Code(_) | Self::Steps { .. } | Self::Depth(_))
    }

    /// Whether the condition holds at the last state of a recording, in which
    /// no instruction follows.
    pub(crate) fn holds(&self, replay: &Replay<'_>) -> bool {
        let machine = &replay.program.machine;
        let depth = machine.depth();
        depth > 0
            && match self {
                Self::Code(all) => all.binary_search(&machine.pc()).is_ok(),
                Self::Steps { code, frame } => {
                    let reached = || code.binary_search(&machine.pc()).is_ok();
                    depth <= *frame as usize || (depth == *frame as usize + 1 && reached())
                }
                Self::Depth(most) => depth <= *most as usize,
                _ => false,
            }
    }

    /// Whether the index shows that nothing can be found in a segment.
    pub(crate) fn misses(&self, segment: &Segment) -> bool {
        if segment.start == segment.end {
            return true;
        }
        match self {
            Self::Memory { memory, start, length } => {
                let Some(last) = length.checked_sub(1) else { return true };
                let last = start.saturating_add(last);
                let page = PAGE as u32;
                !segment
                    .written
                    .get(*memory as usize)
                    .is_some_and(|pages| pages.touches(start / page, last / page))
            }
            _ => false,
        }
    }

    /// Whether the code shows that nothing can ever be found.
    pub(crate) fn is_impossible(&self, module: &Module) -> bool {
        match self {
            Self::Global(_) => !module.code().iter().any(|instr| instr.op == Op::GlobalSet),
            Self::Code(all) => all.is_empty(),
            _ => false,
        }
    }

    /// Runs a replay to `end` and looks at the instructions from tick `from`
    /// on. Stops at the first result, or returns the last one.
    pub(crate) fn search(
        &self,
        module: &Module,
        direction: Direction,
        from: u64,
        mut run: impl FnMut(
            &mut dyn FnMut(&mut Replay<'_>, u64) -> Result<Found, hs_record::ReplayError>,
        ) -> Outcome,
    ) -> Outcome {
        // One copy of the interpreter for each kind keeps the loop short.
        match self {
            Self::Memory { memory, start, length } => {
                let start = u64::from(*start);
                let bytes = Bytes { memory: *memory, start, end: start + u64::from(*length) };
                let mut search = Search::new(bytes, direction, from);
                run(&mut |replay, end| search.run(replay, end))
            }
            Self::Global(address) => {
                let mut search = Search::new(Global(*address), direction, from);
                run(&mut |replay, end| search.run(replay, end))
            }
            Self::Local { frame, index, parameter } => {
                let local = Local { depth: *frame as usize + 1, index: *index, parameter: *parameter, from };
                let mut search = Search::new(local, direction, from);
                run(&mut |replay, end| search.run(replay, end))
            }
            Self::Code(all) => {
                let mut search = Search::new(Code(places(module, all)), direction, from);
                run(&mut |replay, end| search.run(replay, end))
            }
            Self::Steps { code, frame } => {
                let steps = Steps { places: places(module, code), depth: *frame as usize + 1 };
                let mut search = Search::new(steps, direction, from);
                run(&mut |replay, end| search.run(replay, end))
            }
            Self::Depth(most) => {
                let mut search = Search::new(Depth(*most as usize), direction, from);
                run(&mut |replay, end| search.run(replay, end))
            }
        }
    }
}

pub(crate) type Outcome = Result<Found, crate::QueryError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    /// The last result counts.
    Backward,
    /// The first result counts.
    Forward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Found {
    /// The instruction at this tick
    At(u64),
    /// The watched frame is gone, so there is no need to look further.
    Gone,
    Nothing,
}

trait Matches {
    fn step(&self, step: &Step<'_>) -> bool;

    fn host_write(&self, _memory: u32, _address: u64, _length: u64) -> bool {
        false
    }

    /// Whether nothing can be found from here on.
    fn gone(&self, _step: &Step<'_>) -> bool {
        false
    }
}

struct Bytes {
    memory: u32,
    start: u64,
    end: u64,
}

impl Bytes {
    #[inline(always)]
    fn overlaps(&self, start: u64, length: u64) -> bool {
        start < self.end && self.start < start + length && length > 0
    }
}

impl Matches for Bytes {
    #[inline(always)]
    fn step(&self, step: &Step<'_>) -> bool {
        step.written_bytes().is_some_and(|(start, length)| self.overlaps(start, length))
            && step.memory == Some(self.memory)
    }

    fn host_write(&self, memory: u32, address: u64, length: u64) -> bool {
        memory == self.memory && self.overlaps(address, length)
    }
}

struct Global(u32);

impl Matches for Global {
    #[inline(always)]
    fn step(&self, step: &Step<'_>) -> bool {
        step.written_global() == Some(self.0)
    }
}

struct Local {
    depth: usize,
    index: u16,
    parameter: bool,
    from: u64,
}

impl Matches for Local {
    /// Also reports writes to frames that were at the same place earlier. The
    /// call that made the watched frame comes after them, so they are never
    /// the last result.
    #[inline(always)]
    fn step(&self, step: &Step<'_>) -> bool {
        if step.depth == self.depth {
            step.writes_slot(self.index)
        } else {
            self.parameter
                && step.depth + 1 == self.depth
                && matches!(step.instr.op, Op::Call | Op::CallImport | Op::CallIndirect)
        }
    }

    #[inline(always)]
    fn gone(&self, step: &Step<'_>) -> bool {
        step.depth < self.depth
            || (step.depth == self.depth && step.instr.op == Op::Enter && step.tick != self.from)
    }
}

struct Code(Vec<bool>);

impl Matches for Code {
    #[inline(always)]
    fn step(&self, step: &Step<'_>) -> bool {
        self.0[step.pc as usize]
    }
}

/// For each position in the code whether it is wanted.
fn places(module: &Module, wanted: &[u32]) -> Vec<bool> {
    let mut places = vec![false; module.code().len()];
    for pc in wanted {
        if let Some(place) = places.get_mut(*pc as usize) {
            *place = true;
        }
    }
    places
}

struct Steps {
    places: Vec<bool>,
    depth: usize,
}

impl Matches for Steps {
    #[inline(always)]
    fn step(&self, step: &Step<'_>) -> bool {
        step.depth < self.depth || (step.depth == self.depth && self.places[step.pc as usize])
    }
}

struct Depth(usize);

impl Matches for Depth {
    #[inline(always)]
    fn step(&self, step: &Step<'_>) -> bool {
        step.depth <= self.0
    }
}

struct Search<M> {
    matches: M,
    forward: bool,
    from: u64,
    found: Found,
}

impl<M: Matches> Search<M> {
    fn new(matches: M, direction: Direction, from: u64) -> Self {
        Self { matches, forward: direction == Direction::Forward, from, found: Found::Nothing }
    }

    /// The result so far. Can be called again with a later end.
    fn run(&mut self, replay: &mut Replay<'_>, end: u64) -> Result<Found, hs_record::ReplayError> {
        replay.run_probed(end, self)?;
        Ok(self.found)
    }
}

impl<M: Matches> Probe for Search<M> {
    #[inline(always)]
    fn step(&mut self, step: &Step<'_>) -> bool {
        if self.forward {
            if step.tick < self.from {
                return false;
            }
            if self.matches.gone(step) {
                self.found = Found::Gone;
                return true;
            }
        }
        if self.matches.step(step) {
            self.found = Found::At(step.tick);
            return self.forward;
        }
        false
    }

    fn host_write(&mut self, tick: u64, memory: u32, address: u32, length: usize) -> bool {
        if tick >= self.from && self.matches.host_write(memory, u64::from(address), length as u64) {
            self.found = Found::At(tick);
            return self.forward;
        }
        false
    }
}
