//! A module that runs from its start to its end.

use std::sync::Arc;

use hs_jit::Engine;
use hs_vm::{
    CallError, Exit, Export, Extern, ExternType, HostCall, Limits, LinkError, Machine, Module, ModuleError,
    Probe, StateError, Store, Trap,
};

use crate::SavedState;

/// Why a module cannot run as a program.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The module was refused.
    #[error(transparent)]
    Module(#[from] ModuleError),
    /// The module imports something that is not a function.
    #[error("the program needs {module}.{name}, which is not a function")]
    Import {
        /// First part of the name
        module: String,
        /// Second part of the name
        name: String,
    },
    /// The module has no main function.
    #[error("the module has no function `_start` without parameters and results, so it is not a program")]
    NoMain,
    /// The memory and tables of the module could not be created.
    #[error("the program cannot be started")]
    Link(#[from] LinkError),
    /// A function could not be called.
    #[error("the program cannot be started")]
    Call(#[from] CallError),
}

/// Why a program stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// The requested tick is reached.
    Limit,
    /// The next instruction calls a function outside the machine. Its `id` is
    /// the position in the imports of the module.
    Host(HostCall),
    /// The main function returned.
    Returned,
    /// The next instruction fails.
    Trapped(Trap),
}

/// A machine that runs the start function of a module and then its main
/// function.
#[derive(Debug, Clone)]
pub struct Program {
    /// The machine
    pub machine: Machine,
    module: Arc<Module>,
    /// Functions that run one after the other
    entries: Vec<u32>,
    entry: u32,
    engine: Engine,
}

impl Program {
    /// Creates the program at tick 0.
    ///
    /// # Errors
    ///
    /// Returns [`StartError`] if the module is not a program or needs more
    /// than the limits allow.
    pub fn new(module: Arc<Module>, limits: Limits) -> Result<Self, StartError> {
        let mut store = Store::new(limits);
        let mut imports = Vec::new();
        for (position, import) in module.imports().iter().enumerate() {
            let ExternType::Func(ty) = import.ty else {
                return Err(StartError::Import { module: import.module.clone(), name: import.name.clone() });
            };
            imports.push(store.add_host_func(&module.types()[ty as usize], position as u32));
        }
        let main = matches!(module.export("_start"), Some(Export::Func(_)));
        let instance = store.instantiate(&module, &imports)?;
        let main = match store.export(instance, "_start") {
            Some(Extern::Func(func)) if main => func,
            _ => return Err(StartError::NoMain),
        };
        if !store.func_type(main).is_some_and(|ty| ty.params.is_empty() && ty.results.is_empty()) {
            return Err(StartError::NoMain);
        }
        let entries: Vec<u32> = store.start(instance).into_iter().chain([main]).collect();
        let mut machine = Machine::new(store);
        machine.call(entries[0], &[])?;
        let engine = Engine::new(&module);
        Ok(Self { machine, module, entries, entry: 0, engine })
    }

    /// Runs without compiled code from now on. The results are the same.
    pub fn interpret(&mut self) {
        self.engine = Engine::interpreter();
    }

    /// The module.
    #[must_use]
    pub fn module(&self) -> &Arc<Module> {
        &self.module
    }

    /// Runs until the clock shows `limit` or something else happens.
    ///
    /// # Errors
    ///
    /// Returns [`CallError`] if the main function cannot be called. This does
    /// not happen for a program made by [`Self::new`].
    pub fn advance(&mut self, limit: u64) -> Result<Stop, CallError> {
        self.advance_with(|program| program.engine.run(&mut program.machine, limit))
    }

    /// The same as [`Self::advance`], and raises `deepest` to the largest number of
    /// functions that were being executed at the same time.
    ///
    /// # Errors
    ///
    /// As [`Self::advance`].
    pub fn advance_deepest(&mut self, limit: u64, deepest: &mut usize) -> Result<Stop, CallError> {
        self.advance_with(|program| program.engine.run_deepest(&mut program.machine, limit, deepest))
    }

    /// The same with the interpreter, and shows every instruction to a probe. If
    /// the probe stops the program, the result is [`Stop::Limit`].
    ///
    /// # Errors
    ///
    /// As [`Self::advance`].
    pub fn advance_probed<P: Probe>(&mut self, limit: u64, probe: &mut P) -> Result<Stop, CallError> {
        self.advance_with(|program| program.machine.run_probed(limit, probe))
    }

    fn advance_with(&mut self, mut run: impl FnMut(&mut Self) -> Exit) -> Result<Stop, CallError> {
        loop {
            return Ok(match run(self) {
                Exit::Limit => Stop::Limit,
                Exit::Host(call) => Stop::Host(call),
                Exit::Trapped(trap) => Stop::Trapped(trap),
                Exit::Finished => match self.entries.get(self.entry as usize + 1) {
                    // At one tick there is one state: the next function is
                    // always prepared at once.
                    Some(next) => {
                        self.machine.call(*next, &[])?;
                        self.entry += 1;
                        continue;
                    }
                    None => Stop::Returned,
                },
            });
        }
    }

    /// The state without the pages of the memory.
    #[must_use]
    pub fn state(&self) -> SavedState {
        SavedState { entry: self.entry, machine: self.machine.state() }
    }

    /// Takes over a state without the pages of the memory.
    ///
    /// # Errors
    ///
    /// Returns [`StateError`] and changes nothing if the state does not fit.
    pub fn restore(&mut self, state: &SavedState) -> Result<(), StateError> {
        if state.entry as usize >= self.entries.len() {
            return Err(StateError("the running function"));
        }
        self.machine.restore(&state.machine)?;
        self.entry = state.entry;
        Ok(())
    }
}
