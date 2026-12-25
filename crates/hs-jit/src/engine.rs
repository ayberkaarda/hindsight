//! Changes between compiled code and the interpreter.

use std::sync::Arc;

use hs_vm::{Exit, Machine, Module, Op, Probe, Step};

use crate::code::{Code, listing};
use crate::enter::{Reason, enter};

/// Runs machines with compiled code. Copies of an engine share the code.
#[derive(Debug, Clone, Default)]
pub struct Engine {
    /// One for each module. Programs have a single one.
    codes: Vec<Arc<Code>>,
    /// Whether the interpreter does everything
    off: bool,
}

impl Engine {
    /// Whether this processor can run compiled code.
    #[must_use]
    pub fn is_supported() -> bool {
        is_x86_feature_detected!("sse4.1")
            && is_x86_feature_detected!("popcnt")
            && is_x86_feature_detected!("lzcnt")
            && is_x86_feature_detected!("bmi1")
    }

    /// An engine for a module. Copies of it share the compiled code.
    #[must_use]
    pub fn new(module: &Arc<Module>) -> Self {
        let mut engine = Self::default();
        engine.code(module);
        engine
    }

    /// An engine that compiles nothing.
    #[must_use]
    pub fn interpreter() -> Self {
        Self { off: true, ..Self::default() }
    }

    /// An engine whose code does not note which pages it writes. It exists to
    /// measure what that costs; a recording would miss changes.
    #[doc(hidden)]
    #[must_use]
    pub fn without_tracking(module: &Arc<Module>) -> Self {
        let code = Self::is_supported().then(|| Code::new(module, false)).flatten();
        Self { codes: code.map(Arc::new).into_iter().collect(), off: false }
    }

    fn code(&mut self, module: &Arc<Module>) -> Option<&Arc<Code>> {
        let known = self.codes.iter().position(|code| Arc::ptr_eq(&code.module, module));
        let index = match known {
            Some(index) => index,
            None if !self.off && Self::is_supported() => {
                self.codes.push(Arc::new(Code::new(module, true)?));
                self.codes.len() - 1
            }
            None => return None,
        };
        self.codes.get(index)
    }

    /// Number of functions that have been compiled.
    #[must_use]
    pub fn compiled(&self) -> usize {
        self.codes.iter().map(|code| code.count()).sum()
    }

    /// Does the same as [`Machine::run`], with the same state at the end.
    pub fn run(&mut self, machine: &mut Machine, limit: u64) -> Exit {
        loop {
            if machine.tick() >= limit {
                return machine.run(limit);
            }
            let Some(parts) = machine.parts() else { return machine.run(limit) };
            let instance = parts.instance;
            let pc = *parts.pc;
            let Some(code) = self.code(parts.module) else { return machine.run(limit) };
            let mut entry = code.entry(pc);
            if entry.is_none()
                && let Some(function) = code.module.function_at(pc)
                && code.is_open(function)
            {
                code.compile(function);
                entry = code.entry(pc);
            }
            if let Some(entry) = entry {
                // SAFETY: `code` belongs to the module of the parts, `entry` to
                // the position, and the limit is ahead.
                #[allow(unsafe_code, reason = "the conditions are checked right here")]
                let reason = unsafe { enter(parts, entry, limit) };
                match reason {
                    // Fewer instructions than a block has
                    Reason::Limit => return machine.run(limit),
                    Reason::Missing => continue,
                    Reason::Interpret => {}
                }
            }
            let mut pause = Pause { code, instance, moved: false };
            let exit = machine.run_probed(limit, &mut pause);
            if exit != Exit::Limit {
                return exit;
            }
        }
    }

    /// The compiled code of a function as text, if there can be any: for each
    /// line the position of the internal instruction and the instruction of
    /// the processor.
    #[must_use]
    pub fn listing(module: &Module, function: usize) -> Option<Vec<(u32, String)>> {
        listing(module, function)
    }
}

/// Stops the interpreter after at least one instruction, as soon as compiled
/// code can go on.
struct Pause<'c> {
    code: &'c Code,
    instance: u32,
    moved: bool,
}

impl Probe for Pause<'_> {
    fn step(&mut self, step: &Step<'_>) -> bool {
        if !self.moved {
            self.moved = true;
            return false;
        }
        step.instance != self.instance
            || self.code.entry(step.pc).is_some()
            || (step.instr.op == Op::Enter
                && self.code.module.function_at(step.pc).is_some_and(|function| self.code.is_open(function)))
    }
}
