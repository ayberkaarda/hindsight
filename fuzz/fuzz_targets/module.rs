//! Any file: loading it must not panic, and what loads must run within limits.

#![no_main]

use std::sync::Arc;

use hs_vm::{Export, Extern, Limits, Machine, Module, Store};
use libfuzzer_sys::fuzz_target;

const LIMITS: Limits = Limits { memory_pages: 16, table_entries: 10_000, stack_slots: 10_000, call_depth: 1_000 };

fuzz_target!(|bytes: &[u8]| {
    let Ok(module) = Module::new(bytes) else { return };
    let module = Arc::new(module);
    let mut store = Store::new(LIMITS);
    let Ok(instance) = store.instantiate(&module, &[]) else { return };
    let names = module.exports().filter(|(_, export)| matches!(export, Export::Func(_)));
    let functions: Vec<Extern> = names.filter_map(|(name, _)| store.export(instance, name)).collect();
    let mut machine = Machine::new(store);
    for function in functions {
        let Extern::Func(function) = function else { continue };
        if machine.call(function, &[]).is_ok() {
            machine.run(machine.tick() + 10_000);
        }
    }
});
