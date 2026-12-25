//! `speed MODULE [ARGUMENT]...` runs a program with all engines and prints a
//! row for `docs/benchmarks.md`. `speed kernels` runs the published set.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a tool for developers")]

use std::sync::Arc;
use std::time::Instant;

use hs_jit::Engine;
use hs_vm::{Exit, Extern, ExternType, Limits, Machine, Module, Store};

const KERNELS: &str = "guests/rust/target/wasm32-wasip1/release/kernels.wasm";
/// The programs and how often they repeat their work
const SET: [(&str, u32); 6] =
    [("sieve", 40), ("planets", 10), ("matrices", 80), ("calls", 150), ("words", 60), ("sort", 40)];
const RUNS: usize = 5;

/// Changes of the memory and the result of a WASI function. The programs only
/// read their arguments and print a line.
fn wasi(name: &str, given: &[u64], arguments: &[String], memory: &[u8]) -> (Vec<(u32, Vec<u8>)>, u32) {
    let number = |address: u64| {
        let start = address as u32 as usize;
        u32::from_le_bytes(memory[start..start + 4].try_into().unwrap())
    };
    let size: usize = arguments.iter().map(|argument| argument.len() + 1).sum();
    let mut writes = Vec::new();
    let mut write = |address: u64, value: usize| {
        writes.push((address as u32, (value as u32).to_le_bytes().to_vec()));
    };
    match name {
        "args_sizes_get" => {
            write(given[0], arguments.len());
            write(given[1], size);
        }
        "args_get" => {
            let mut place = given[1];
            for (index, argument) in (0..).zip(arguments) {
                write(given[0] + index * 4, place as usize);
                place += argument.len() as u64 + 1;
            }
            writes.push((given[1] as u32, (arguments.join("\0") + "\0").into_bytes()));
        }
        "environ_sizes_get" => {
            write(given[0], 0);
            write(given[1], 0);
        }
        "environ_get" => {}
        "fd_write" => {
            let sum: u32 = (0..given[2]).map(|index| number(given[1] + index * 8 + 4)).sum();
            write(given[3], sum as usize);
        }
        other => panic!("the program calls {other}"),
    }
    (writes, 0)
}

/// Runs the program and returns the time in seconds and the executed internal
/// instructions.
fn own(module: &Arc<Module>, arguments: &[String], mut engine: Engine) -> (f64, u64) {
    let mut store = Store::new(Limits::default());
    let mut imports = Vec::new();
    for (index, import) in module.imports().iter().enumerate() {
        let ExternType::Func(ty) = import.ty else { panic!("an import that is no function") };
        imports.push(store.add_host_func(&module.types()[ty as usize], index as u32));
    }
    let instance = store.instantiate(module, &imports).unwrap();
    let Some(Extern::Func(start)) = store.export(instance, "_start") else { panic!("no program") };
    let mut machine = Machine::new(store);
    machine.call(start, &[]).unwrap();
    let begin = Instant::now();
    loop {
        match engine.run(&mut machine, u64::MAX) {
            Exit::Host(call) => {
                let ty = machine.store.func_type(call.func).unwrap();
                let given = machine.host_arguments(ty.params.len()).to_vec();
                let name = &module.imports()[call.id as usize].name;
                let (writes, result) =
                    wasi(name, &given, arguments, machine.store.memory(0).unwrap().bytes());
                for (address, bytes) in writes {
                    machine.store.memory_mut(0).unwrap().write(address, &bytes).unwrap();
                }
                machine.finish_host_call(&[u64::from(result)]).unwrap();
            }
            Exit::Finished => return (begin.elapsed().as_secs_f64(), machine.tick()),
            exit => panic!("{exit:?}"),
        }
    }
}

/// The two other runtimes have nearly the same interface.
macro_rules! other {
    ($name:ident, $runtime:ident, $instantiate:ident) => {
        fn $name(bytes: &[u8], arguments: &[String]) -> f64 {
            let engine = $runtime::Engine::default();
            let module = $runtime::Module::new(&engine, bytes).unwrap();
            let mut store = $runtime::Store::new(&engine, ());
            let mut linker = $runtime::Linker::new(&engine);
            for import in module.imports() {
                let $runtime::ExternType::Func(ty) = import.ty().clone() else { panic!("no function") };
                let (name, arguments) = (import.name().to_owned(), arguments.to_vec());
                let answer = move |mut caller: $runtime::Caller<'_, ()>,
                                   given: &[$runtime::Val],
                                   results: &mut [$runtime::Val]| {
                    let given: Vec<u64> = given
                        .iter()
                        .map(|value| value.i32().map_or(0, |value| u64::from(value as u32)))
                        .collect();
                    let memory = caller.get_export("memory").and_then($runtime::Extern::into_memory).unwrap();
                    let (writes, result) = wasi(&name, &given, &arguments, memory.data(&caller));
                    for (address, bytes) in writes {
                        memory.write(&mut caller, address as usize, &bytes).unwrap();
                    }
                    results[0] = $runtime::Val::I32(result as i32);
                    Ok(())
                };
                linker.func_new(import.module(), import.name(), ty, answer).unwrap();
            }
            let instance = linker.$instantiate(&mut store, &module).unwrap();
            let start = instance.get_typed_func::<(), ()>(&mut store, "_start").unwrap();
            let begin = Instant::now();
            start.call(&mut store, ()).unwrap();
            begin.elapsed().as_secs_f64()
        }
    };
}

other!(with_wasmtime, wasmtime, instantiate);
other!(with_wasmi, wasmi, instantiate_and_start);

/// The middle of some runs, in seconds.
fn middle(mut run: impl FnMut() -> f64) -> f64 {
    let mut times: Vec<_> = (0..RUNS).map(|_| run()).collect();
    times.sort_by(f64::total_cmp);
    times[RUNS / 2]
}

/// Prints a row and returns how many times faster compiled code is.
fn row(name: &str, path: &str, arguments: &[String]) -> f64 {
    let bytes = std::fs::read(path).unwrap();
    let module = Arc::new(Module::new(&bytes).unwrap());
    let ticks = own(&module, arguments, Engine::new(&module)).1;
    let interpreted = middle(|| own(&module, arguments, Engine::interpreter()).0);
    // Every run compiles again.
    let compiled = middle(|| own(&module, arguments, Engine::new(&module)).0);
    let untracked = middle(|| own(&module, arguments, Engine::without_tracking(&module)).0);
    let wasmi = middle(|| with_wasmi(&bytes, arguments));
    let wasmtime = middle(|| with_wasmtime(&bytes, arguments));
    println!(
        "| {name} | {:.0} | {:.0} | {:.0} | {:.0} | {:.0} | {:.1}× | {:.2}× | {:.1}× | {:.0} % |",
        ticks as f64 / 1e6,
        wasmi * 1e3,
        interpreted * 1e3,
        compiled * 1e3,
        wasmtime * 1e3,
        interpreted / compiled,
        interpreted / wasmi,
        compiled / wasmtime,
        (compiled / untracked - 1.0) * 100.0,
    );
    interpreted / compiled
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    println!(
        "| Program | Million instructions | wasmi, ms | Interpreter, ms | Compiled, ms | Wasmtime, ms \
         | Compiled is faster by | Interpreter to wasmi | Compiled to Wasmtime | Cost of tracking pages |\n\
         |---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
    );
    if arguments[0] != "kernels" {
        row(&arguments[0], &arguments[0], &arguments);
        return;
    }
    let mut product = 1.0;
    for (name, rounds) in SET {
        product *= row(name, KERNELS, &["kernels".to_owned(), name.to_owned(), rounds.to_string()]);
    }
    println!("\nGeometric mean of the gain: {:.1}×", f64::powf(product, 1.0 / SET.len() as f64));
}
