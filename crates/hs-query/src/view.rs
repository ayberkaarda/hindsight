//! Reading a state.

use hs_record::Program;

/// A function that is being executed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position {
    /// Number of the function in the module, imported functions included
    pub function: u32,
    /// The next instruction of the innermost function, and the call in all
    /// others
    pub pc: u32,
    /// First slot of the function on the stack
    pub base: u32,
    /// Number of parameters
    pub parameters: u16,
    /// Values of the parameters and locals. Before the first instruction of a
    /// function only the parameters have values.
    pub locals: Vec<u64>,
}

/// The functions that are being executed, outermost first.
#[must_use]
pub fn frames(program: &Program) -> Vec<Position> {
    let (machine, module) = (&program.machine, program.module());
    let (mut pc, mut base) = (machine.pc(), machine.base());
    let mut all = Vec::with_capacity(machine.depth());
    for (index, frame) in machine.frames().iter().enumerate().rev() {
        if let Some(position) = module.function_at(pc) {
            let function = &module.functions()[position];
            let parameters = module.types()[function.ty as usize].params.len();
            let entered = pc != function.code.start;
            let count = if entered { function.local_types().count() } else { parameters };
            let slots = base..base + count as u32;
            all.push(Position {
                function: module.imported_funcs() + position as u32,
                pc,
                base,
                parameters: parameters as u16,
                locals: slots.filter_map(|slot| machine.stack_slot(slot)).collect(),
            });
        }
        if index > 0 {
            // A state from a damaged file can say that the call is before the
            // first instruction.
            (pc, base) = (frame.return_pc.saturating_sub(1), frame.return_base);
        }
    }
    all.reverse();
    all
}
