//! Compares the virtual machine with Wasmtime on random programs.
//!
//! [`check`] turns random bytes into a valid module, runs every exported
//! function in both runtimes and compares results, traps, globals and memory.
//! The own machine runs with the interpreter and with compiled code, each once
//! at a stretch and once in small steps. All four must end in the same state at
//! the same tick.

mod program;

use std::sync::Arc;

use arbitrary::Unstructured;
use hs_jit::Engine;
use hs_vm::{Exit, Extern, ExternType, Limits, LinkError, Machine, Module, Store, Trap, ValType};
use wasm_smith::Config;

/// Small limits keep each program fast.
const LIMITS: Limits =
    Limits { memory_pages: 64, table_entries: 100_000, stack_slots: 1 << 20, call_depth: 1 << 17 };
/// Loops and calls that a program may start before it is stopped.
const FUEL: u32 = 2_000;
/// Native stack for compiled code; the thread needs more than this.
const OTHER_STACK: usize = 3 << 19;
/// Far more instructions than the fuel allows.
const TICKS: u64 = 50_000_000;

/// What became of one input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The bytes were not enough for a module, or it could not be compared.
    Unused,
    /// Both runtimes agree.
    Agreed {
        /// Number of compared function calls
        calls: u32,
        /// Number of executed internal instructions
        ticks: u64,
    },
}

/// A difference between the runtimes, with the module.
#[derive(Debug, Clone)]
pub struct Finding {
    /// What differs
    pub text: String,
    /// The module in the binary format
    pub module: Vec<u8>,
}

/// Builds a module from the bytes and compares both runtimes.
///
/// # Errors
///
/// Returns the [`Finding`] if they differ.
pub fn check(bytes: &[u8]) -> Result<Verdict, Box<Finding>> {
    let mut input = Unstructured::new(bytes);
    // Both kinds of programs, see `program`.
    let module = if input.ratio(1, 3).unwrap_or(false) {
        smith(&mut input)
    } else {
        program::generate(&mut input).ok()
    };
    let Some(module) = module else { return Ok(Verdict::Unused) };
    compare(&module, &mut input).map_err(|text| Box::new(Finding { text, module }))
}

fn smith(input: &mut Unstructured<'_>) -> Option<Vec<u8>> {
    let config = Config {
        compact_imports_enabled: false,
        exceptions_enabled: false,
        export_everything: true,
        extended_const_enabled: false,
        gc_enabled: false,
        max_imports: 8,
        max_instructions: 400,
        max_memories: 1,
        max_memory32_bytes: 1 << 21,
        max_table_elements: 1_000,
        max_tables: 3,
        memory64_enabled: false,
        min_funcs: 1,
        relaxed_simd_enabled: false,
        shared_everything_threads_enabled: false,
        simd_enabled: false,
        tail_call_enabled: false,
        threads_enabled: false,
        wide_arithmetic_enabled: false,
        ..Config::default()
    };
    let mut module = wasm_smith::Module::new(config, input).ok()?;
    module.ensure_termination(FUEL).ok()?;
    Some(module.to_bytes())
}

/// The values of a call as slots, or its trap.
type Outcome = Result<Vec<u64>, Trap>;

/// One of the two runtimes, or one way to use it.
trait Runtime {
    fn call(&mut self, name: &str, arguments: &[u64]) -> Result<Option<Outcome>, String>;
    fn global(&mut self, name: &str) -> Option<u64>;
    fn memory(&mut self, name: &str) -> Option<&[u8]>;
}

fn compare(bytes: &[u8], input: &mut Unstructured<'_>) -> Result<Verdict, String> {
    let module = Module::new(bytes).map_err(|error| format!("a valid module is refused: {error}"))?;
    let module = Arc::new(module);
    let step = 1 + u64::from(input.arbitrary::<u8>().unwrap_or(0));
    let own = Own::new(&module, u64::MAX, Engine::interpreter())?;
    let engine = Engine::new(&module);
    let mut ways = Vec::new();
    for (name, step, engine) in [
        ("small steps", step, Engine::interpreter()),
        ("compiled code", u64::MAX, engine.clone()),
        ("compiled code in small steps", step, engine),
    ] {
        let way = Own::new(&module, step, engine)?;
        if way.as_ref().err() != own.as_ref().err() {
            return Err(format!("instantiation: {:?} instead of {:?} with {name}", way.err(), own.err()));
        }
        ways.extend(way.map(|way| (name, way)));
    }
    let (mut own, mut other) = match (own, Other::new(bytes, &module)?) {
        (Ok(own), Ok(other)) => (own, other),
        (Err(own), Err(other)) if own == other => return Ok(Verdict::Agreed { calls: 0, ticks: 0 }),
        (own, other) => {
            return Err(format!("instantiation: {:?} instead of {:?}", own.err(), other.err()));
        }
    };

    let mut calls = 0;
    for (name, export) in module.exports() {
        let hs_vm::Export::Func(index) = export else { continue };
        let Some(ty) = function_type(&module, index) else { continue };
        let arguments: Vec<u64> = ty.params.iter().map(|ty| argument(*ty, input)).collect();
        let expected = other.call(name, &arguments)?;
        let result = own.call(name, &arguments)?;
        for (way, steps) in &mut ways {
            let stepped = steps.call(name, &arguments)?;
            let text = |what: &str| format!("{name}{arguments:x?}: {what} with {way}");
            if stepped != result || steps.machine.tick() != own.machine.tick() {
                return Err(text(&format!("{stepped:x?} instead of {result:x?}")));
            }
            if own.machine.state() != steps.machine.state() {
                return Err(text("another state"));
            }
            for address in 0..own.machine.store.memories() as u32 {
                let (one, two) = (own.machine.store.memory(address), steps.machine.store.memory(address));
                let (Some(one), Some(two)) = (one, two) else { return Err(text("no memory")) };
                // Moving the state writes all pages.
                let moved = steps.step != u64::MAX;
                if one.bytes() != two.bytes() || !(moved || one.written_pages().eq(two.written_pages())) {
                    return Err(text("another memory"));
                }
            }
        }
        let (Some(expected), Some(result)) = (expected, result) else {
            return Ok(Verdict::Agreed { calls, ticks: own.machine.tick() });
        };
        if result != expected {
            return Err(format!("{name}{arguments:x?}: {result:x?} instead of {expected:x?}"));
        }
        calls += 1;
        // After a trap the instances stay usable, so their state is compared too.
        for (name, export) in module.exports() {
            match export {
                hs_vm::Export::Global(_) => {
                    let (own, other) = (own.global(name), other.global(name));
                    if own != other {
                        return Err(format!("global {name}: {own:x?} instead of {other:x?}"));
                    }
                }
                hs_vm::Export::Memory(_) => {
                    let expected = other.memory(name);
                    if own.memory(name) != expected {
                        return Err(format!("memory {name} differs"));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(Verdict::Agreed { calls, ticks: own.machine.tick() })
}

fn function_type(module: &Module, index: u32) -> Option<&hs_vm::FuncType> {
    let index = index.checked_sub(module.imported_funcs())?;
    let function = module.functions().get(index as usize)?;
    module.types().get(function.ty as usize)
}

fn argument(ty: ValType, input: &mut Unstructured<'_>) -> u64 {
    let raw: u64 = input.arbitrary().unwrap_or(0);
    // Small numbers reach more code than random ones.
    let raw = if raw & 3 == 0 { raw >> 58 } else { raw };
    match ty {
        ValType::I32 | ValType::F32 => raw & 0xffff_ffff,
        ValType::I64 | ValType::F64 => raw,
        ValType::FuncRef | ValType::ExternRef => 0,
    }
}

/// The result of every imported function: a small number made from the
/// arguments.
fn host_results(arguments: &[u64], results: &[ValType]) -> Vec<u64> {
    let sum = arguments.iter().fold(7_u64, |sum, argument| sum.wrapping_mul(31).wrapping_add(*argument));
    results.iter().map(|ty| import_value(*ty, sum % 100)).collect()
}

fn import_value(ty: ValType, number: u64) -> u64 {
    match ty {
        ValType::I32 | ValType::I64 => number,
        ValType::F32 => u64::from((number as f32).to_bits()),
        ValType::F64 => (number as f64).to_bits(),
        ValType::FuncRef | ValType::ExternRef => 0,
    }
}

struct Own {
    machine: Machine,
    instance: u32,
    step: u64,
    engine: Engine,
    /// Another machine for the same module. When a run in small steps stops,
    /// the state sometimes moves there, and the run continues in it.
    spare: Machine,
    stops: u32,
}

impl Own {
    fn new(module: &Arc<Module>, step: u64, engine: Engine) -> Result<Result<Self, Trap>, String> {
        let mut store = Store::new(LIMITS);
        let imports: Vec<_> = module
            .imports()
            .iter()
            .map(|import| match import.ty {
                ExternType::Func(ty) => Ok(store.add_host_func(&module.types()[ty as usize], 0)),
                ExternType::Table(ty) => store.add_table(ty),
                ExternType::Memory(ty) => store.add_memory(ty),
                ExternType::Global(ty) => store.add_global(ty, import_value(ty.value, 5)),
            })
            .collect::<Result<_, _>>()
            .map_err(|error| error.to_string())?;
        let instance = match store.instantiate(module, &imports) {
            Ok(instance) => instance,
            Err(LinkError::Trap(trap)) => return Ok(Err(trap)),
            Err(error) => return Err(format!("cannot link: {error}")),
        };
        let start = store.start(instance);
        let machine = Machine::new(store);
        let mut own = Self { spare: machine.clone(), machine, instance, step, engine, stops: 0 };
        if let Some(start) = start {
            match own.run(start, &[])? {
                Some(Err(trap)) => return Ok(Err(trap)),
                Some(Ok(_)) => {}
                None => return Err("the start function does not end".to_owned()),
            }
        }
        Ok(Ok(own))
    }

    fn move_state(&mut self) -> Result<(), String> {
        let state = self.machine.state();
        self.spare.restore(&state).map_err(|error| error.to_string())?;
        for address in 0..self.machine.store.memories() as u32 {
            let from = self.machine.store.memory(address).ok_or("no memory")?;
            let to = self.spare.store.memory_mut(address).ok_or("no memory")?;
            to.write(0, from.bytes()).map_err(|error| error.to_string())?;
        }
        if self.spare.state() != state {
            return Err("the restored state differs".to_owned());
        }
        std::mem::swap(&mut self.machine, &mut self.spare);
        Ok(())
    }

    fn run(&mut self, func: u32, arguments: &[u64]) -> Result<Option<Outcome>, String> {
        let ty = self.machine.store.func_type(func).cloned().ok_or("unknown function")?;
        if self.machine.store.host_id(func).is_some() {
            return Ok(Some(Ok(host_results(arguments, &ty.results))));
        }
        let end = self.machine.tick() + TICKS;
        self.machine.call(func, arguments).map_err(|error| error.to_string())?;
        loop {
            let limit = self.machine.tick().saturating_add(self.step).min(end);
            match self.engine.run(&mut self.machine, limit) {
                Exit::Limit if self.machine.tick() == end => return Ok(None),
                Exit::Limit if self.machine.tick() == limit => {
                    self.stops += 1;
                    if self.stops.is_power_of_two() {
                        self.move_state()?;
                    }
                }
                Exit::Limit => return Err("stopped at the wrong tick".to_owned()),
                Exit::Finished => return Ok(Some(Ok(self.machine.results(ty.results.len()).to_vec()))),
                Exit::Trapped(Trap::UndefinedElement) => return Ok(Some(Err(Trap::TableOutOfBounds))),
                Exit::Trapped(trap) => return Ok(Some(Err(trap))),
                Exit::Host(call) => {
                    let ty = self.machine.store.func_type(call.func).ok_or("unknown host function")?;
                    let results = host_results(self.machine.host_arguments(ty.params.len()), &ty.results);
                    self.machine.finish_host_call(&results).map_err(|error| error.to_string())?;
                }
            }
        }
    }
}

impl Runtime for Own {
    fn call(&mut self, name: &str, arguments: &[u64]) -> Result<Option<Outcome>, String> {
        let Some(Extern::Func(func)) = self.machine.store.export(self.instance, name) else {
            return Err(format!("no function {name}"));
        };
        let ty = self.machine.store.func_type(func).cloned();
        let mut outcome = self.run(func, arguments)?;
        if let (Some(Ok(values)), Some(ty)) = (&mut outcome, ty) {
            for (value, ty) in values.iter_mut().zip(&ty.results) {
                *value = comparable(*value, *ty);
            }
        }
        Ok(outcome)
    }

    fn global(&mut self, name: &str) -> Option<u64> {
        let Extern::Global(address) = self.machine.store.export(self.instance, name)? else { return None };
        self.machine.store.global(address).map(|(value, ty)| comparable(value, ty))
    }

    fn memory(&mut self, name: &str) -> Option<&[u8]> {
        let Extern::Memory(address) = self.machine.store.export(self.instance, name)? else { return None };
        self.machine.store.memory(address).map(hs_vm::Memory::bytes)
    }
}

/// References of different runtimes can only be compared with null.
fn comparable(value: u64, ty: ValType) -> u64 {
    if ty.is_reference() { u64::from(value != 0) } else { value }
}

/// Applies the same limits as [`Store`].
struct Limiter {
    table_entries: usize,
}

impl wasmtime::ResourceLimiter for Limiter {
    fn memory_growing(&mut self, _: usize, desired: usize, maximum: Option<usize>) -> wasmtime::Result<bool> {
        Ok(desired <= LIMITS.memory_pages as usize * hs_vm::WASM_PAGE
            && maximum.is_none_or(|maximum| desired <= maximum))
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let total = self.table_entries - current + desired;
        let fits = total <= LIMITS.table_entries as usize && maximum.is_none_or(|maximum| desired <= maximum);
        if fits {
            self.table_entries = total;
        }
        Ok(fits)
    }
}

struct Other {
    store: wasmtime::Store<Limiter>,
    instance: wasmtime::Instance,
}

impl Other {
    fn new(bytes: &[u8], module: &Module) -> Result<Result<Self, Trap>, String> {
        let text = |error: wasmtime::Error| format!("the other runtime failed: {error:#}");
        let mut config = wasmtime::Config::new();
        config.cranelift_nan_canonicalization(true).max_wasm_stack(OTHER_STACK);
        let engine = wasmtime::Engine::new(&config).map_err(text)?;
        let compiled = wasmtime::Module::new(&engine, bytes).map_err(text)?;
        let mut store = wasmtime::Store::new(&engine, Limiter { table_entries: 0 });
        store.limiter(|limiter| limiter);
        let mut imports = Vec::new();
        for (import, own) in compiled.imports().zip(module.imports()) {
            imports.push(match (import.ty(), own.ty) {
                (wasmtime::ExternType::Func(ty), ExternType::Func(own)) => {
                    let results = module.types()[own as usize].results.clone();
                    wasmtime::Func::new(&mut store, ty, move |_, arguments, output| {
                        let arguments: Vec<_> = arguments.iter().map(slot).collect();
                        for ((value, ty), output) in
                            host_results(&arguments, &results).into_iter().zip(&results).zip(output)
                        {
                            *output = value_of(value, *ty);
                        }
                        Ok(())
                    })
                    .into()
                }
                (wasmtime::ExternType::Global(ty), ExternType::Global(own)) => {
                    let value = value_of(import_value(own.value, 5), own.value);
                    wasmtime::Global::new(&mut store, ty, value).map_err(text)?.into()
                }
                (ty, _) => ty.default_value(&mut store).map_err(text)?,
            });
        }
        match wasmtime::Instance::new(&mut store, &compiled, &imports) {
            Ok(instance) => Ok(Ok(Self { store, instance })),
            Err(error) => trap(&error).map(Err),
        }
    }
}

impl Runtime for Other {
    fn call(&mut self, name: &str, arguments: &[u64]) -> Result<Option<Outcome>, String> {
        let func = self.instance.get_func(&mut self.store, name).ok_or("unknown function")?;
        let ty = func.ty(&self.store);
        let arguments: Vec<_> = ty
            .params()
            .zip(arguments)
            .map(|(ty, value)| match ty {
                wasmtime::ValType::I32 => wasmtime::Val::I32(*value as i32),
                wasmtime::ValType::I64 => wasmtime::Val::I64(*value as i64),
                wasmtime::ValType::F32 => wasmtime::Val::F32(*value as u32),
                wasmtime::ValType::F64 => wasmtime::Val::F64(*value),
                wasmtime::ValType::Ref(ty) => wasmtime::Val::null_ref(ty.heap_type()),
                wasmtime::ValType::V128 => wasmtime::Val::V128(0.into()),
            })
            .collect();
        let mut results = vec![wasmtime::Val::I32(0); ty.results().len()];
        match func.call(&mut self.store, &arguments, &mut results) {
            Ok(()) => Ok(Some(Ok(results.iter().map(slot).collect()))),
            // Compiled code uses the native stack and reaches its end earlier.
            Err(error) => trap(&error).map(|trap| (trap != Trap::StackExhausted).then_some(Err(trap))),
        }
    }

    fn global(&mut self, name: &str) -> Option<u64> {
        let global = self.instance.get_global(&mut self.store, name)?;
        Some(slot(&global.get(&mut self.store)))
    }

    fn memory(&mut self, name: &str) -> Option<&[u8]> {
        let memory = self.instance.get_memory(&mut self.store, name)?;
        Some(memory.data(&self.store))
    }
}

fn slot(value: &wasmtime::Val) -> u64 {
    match value {
        wasmtime::Val::I32(value) => u64::from(*value as u32),
        wasmtime::Val::I64(value) => *value as u64,
        wasmtime::Val::F32(value) => u64::from(*value),
        wasmtime::Val::F64(value) => *value,
        wasmtime::Val::FuncRef(value) => u64::from(value.is_some()),
        _ => 0,
    }
}

fn value_of(value: u64, ty: ValType) -> wasmtime::Val {
    match ty {
        ValType::I32 => wasmtime::Val::I32(value as i32),
        ValType::I64 => wasmtime::Val::I64(value as i64),
        ValType::F32 => wasmtime::Val::F32(value as u32),
        ValType::F64 => wasmtime::Val::F64(value),
        ValType::FuncRef => wasmtime::Val::FuncRef(None),
        ValType::ExternRef => wasmtime::Val::null_extern_ref(),
    }
}

fn trap(error: &wasmtime::Error) -> Result<Trap, String> {
    use wasmtime::Trap as Theirs;
    let Some(trap) = error.downcast_ref::<Theirs>() else {
        return Err(format!("the other runtime failed: {error:#}"));
    };
    Ok(match trap {
        Theirs::UnreachableCodeReached => Trap::Unreachable,
        Theirs::MemoryOutOfBounds => Trap::MemoryOutOfBounds,
        // Wasmtime reports a bad index of an indirect call and of a table
        // access in the same way, see `Own::run`.
        Theirs::TableOutOfBounds => Trap::TableOutOfBounds,
        Theirs::IndirectCallToNull => Trap::UninitializedElement,
        Theirs::BadSignature => Trap::IndirectCallTypeMismatch,
        Theirs::IntegerDivisionByZero => Trap::DivisionByZero,
        Theirs::IntegerOverflow => Trap::IntegerOverflow,
        Theirs::BadConversionToInteger => Trap::InvalidConversion,
        Theirs::StackOverflow => Trap::StackExhausted,
        other => return Err(format!("the other runtime stopped with {other:?}")),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn random(case: u64) -> Vec<u8> {
        let mut state = case;
        (0..12_000)
            .map(|_| {
                state = state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
                (state >> 56) as u8
            })
            .collect()
    }

    /// Agreement means nothing for an instruction that no program contains.
    #[test]
    fn random_programs_contain_every_instruction() {
        let mut found = HashSet::new();
        for case in 0..300 {
            let bytes = random(case);
            let written = program::generate(&mut Unstructured::new(&bytes)).ok();
            for module in [written, smith(&mut Unstructured::new(&bytes))].into_iter().flatten() {
                found.extend(Module::new(&module).unwrap().code().iter().map(|instr| instr.op));
            }
        }
        let missing: Vec<_> = hs_vm::Op::ALL.iter().filter(|op| !found.contains(op)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn a_few_programs_agree() {
        for case in 0..40 {
            if let Err(finding) = check(&random(case)) {
                panic!("case {case}: {}", finding.text);
            }
        }
    }
}
