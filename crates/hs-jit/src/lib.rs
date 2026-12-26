//! Runs programs as x86-64 code.
//!
//! A function is compiled when it is called for the first time: each internal
//! instruction becomes a few instructions of the processor, in the same order.
//! The compiled code does only what is common. For everything else, also for
//! every instruction that fails, it stops in front of the instruction, and the
//! interpreter executes it. So there is one place that decides about traps,
//! and the state is always one that the interpreter can continue from.
//!
//! On a processor without the needed instructions the interpreter does all the
//! work.

#[cfg(target_arch = "x86_64")]
mod cache;
#[cfg(target_arch = "x86_64")]
mod code;
#[cfg(target_arch = "x86_64")]
mod compile;
#[cfg(target_arch = "x86_64")]
mod engine;
#[cfg(target_arch = "x86_64")]
mod enter;
#[cfg(target_arch = "x86_64")]
mod float;

#[cfg(target_arch = "x86_64")]
pub use engine::Engine;

#[cfg(not(target_arch = "x86_64"))]
mod interpret {
    use std::sync::Arc;

    use hs_vm::{Exit, Machine, Module, Probe, Step};

    /// Runs machines, here with the interpreter only.
    #[derive(Debug, Clone, Default)]
    pub struct Engine;

    impl Engine {
        /// Whether this processor can run compiled code.
        #[must_use]
        pub fn is_supported() -> bool {
            false
        }

        /// An engine for a module. Copies of it share the compiled code.
        #[must_use]
        pub fn new(_module: &Arc<Module>) -> Self {
            Self
        }

        /// An engine that compiles nothing.
        #[must_use]
        pub fn interpreter() -> Self {
            Self
        }

        /// The same here, because nothing is compiled.
        #[doc(hidden)]
        #[must_use]
        pub fn without_tracking(_module: &Arc<Module>) -> Self {
            Self
        }

        /// Number of functions that have been compiled.
        #[must_use]
        pub fn compiled(&self) -> usize {
            0
        }

        /// Does the same as [`Machine::run`].
        pub fn run(&mut self, machine: &mut Machine, limit: u64) -> Exit {
            machine.run(limit)
        }

        /// The same, and raises `deepest` to the largest number of functions
        /// that were being executed at the same time.
        pub fn run_deepest(&mut self, machine: &mut Machine, limit: u64, deepest: &mut usize) -> Exit {
            struct Deepest<'d>(&'d mut usize);
            impl Probe for Deepest<'_> {
                fn step(&mut self, step: &Step<'_>) -> bool {
                    *self.0 = step.depth.max(*self.0);
                    false
                }
            }
            let exit = machine.run_probed(limit, &mut Deepest(deepest));
            *deepest = machine.depth().max(*deepest);
            exit
        }

        /// The compiled code of a function as text, if there can be any.
        #[must_use]
        pub fn listing(_module: &Module, _function: usize) -> Option<Vec<(u32, String)>> {
            None
        }
    }
}

#[cfg(not(target_arch = "x86_64"))]
pub use interpret::Engine;
