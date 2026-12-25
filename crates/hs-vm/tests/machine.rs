//! Behaviour that the official suite does not cover.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::sync::Arc;

use hs_vm::{Exit, Extern, FuncType, Limits, LinkError, Machine, Module, ModuleError, Store, Trap, ValType};

fn module(text: &str) -> Arc<Module> {
    Arc::new(Module::new(&wat::parse_str(text).unwrap()).unwrap())
}

fn started(text: &str, name: &str, arguments: &[u64], limits: Limits) -> Machine {
    let mut store = Store::new(limits);
    let instance = store.instantiate(&module(text), &[]).unwrap();
    let Some(Extern::Func(func)) = store.export(instance, name) else { panic!("no function {name}") };
    let mut machine = Machine::new(store);
    machine.call(func, arguments).unwrap();
    machine
}

const COUNT: &str = "(module (func (export \"f\") (param i32) (result i32) (local i32)
    (loop
      (local.set 1 (i32.add (local.get 1) (local.get 0)))
      (br_if 0 (local.tee 0 (i32.sub (local.get 0) (i32.const 1)))))
    (local.get 1)))";

#[test]
fn a_run_stops_at_every_tick() {
    let mut whole = started(COUNT, "f", &[10], Limits::default());
    assert_eq!(whole.run(u64::MAX), Exit::Finished);
    assert_eq!(whole.results(1), [55]);
    let mut steps = started(COUNT, "f", &[10], Limits::default());
    for tick in 1..whole.tick() {
        assert_eq!(steps.run(tick), Exit::Limit);
        assert_eq!(steps.tick(), tick);
    }
    assert_eq!(steps.run(whole.tick()), Exit::Finished);
    assert_eq!(steps.results(1), [55]);
    // A finished machine stays finished.
    assert_eq!(steps.run(u64::MAX), Exit::Finished);
    assert_eq!(steps.tick(), whole.tick());
}

#[test]
fn a_trap_does_not_count_as_a_tick() {
    let text = "(module (memory 1) (func (export \"f\") (param i32)
        (i32.store (i32.const 8) (i32.const 1))
        (i32.store (local.get 0) (i32.const 1))))";
    let mut machine = started(text, "f", &[65533], Limits::default());
    // enter, two constants, store, constant
    assert_eq!(machine.run(u64::MAX), Exit::Trapped(Trap::MemoryOutOfBounds));
    assert_eq!(machine.tick(), 5);
    assert_eq!(machine.run(u64::MAX), Exit::Trapped(Trap::MemoryOutOfBounds));
    let memory = machine.store.memory(0).unwrap();
    assert_eq!(&memory.bytes()[65532..], [0; 4], "a store that traps writes nothing");
    assert_eq!(memory.written_pages().collect::<Vec<_>>(), [0]);
}

#[test]
fn written_pages_include_both_sides_of_a_border() {
    let text = "(module (memory 1) (func (export \"f\")
        (i64.store (i32.const 8188) (i64.const -1))
        (memory.fill (i32.const 40959) (i32.const 1) (i32.const 2))
        (memory.fill (i32.const 65536) (i32.const 1) (i32.const 0))))";
    let mut machine = started(text, "f", &[], Limits::default());
    assert_eq!(machine.run(u64::MAX), Exit::Finished);
    let memory = machine.store.memory_mut(0).unwrap();
    assert_eq!(memory.written_pages().collect::<Vec<_>>(), [1, 2, 9, 10]);
    memory.clear_written();
    assert_eq!(memory.written_pages().count(), 0);
}

#[test]
fn memory_grows_up_to_the_limit_only() {
    let text = "(module (memory 1) (func (export \"f\") (param i32) (result i32)
        (memory.grow (local.get 0))))";
    let limits = Limits { memory_pages: 3, ..Limits::default() };
    for (pages, result) in
        [(0, 1), (2, 1), (3, u64::from(u32::MAX)), (u64::from(u32::MAX), u64::from(u32::MAX))]
    {
        let mut machine = started(text, "f", &[pages], limits);
        assert_eq!(machine.run(u64::MAX), Exit::Finished);
        assert_eq!(machine.results(1), [result], "{pages} pages");
    }
    let mut store = Store::new(Limits { memory_pages: 0, ..limits });
    assert_eq!(store.instantiate(&module(text), &[]), Err(LinkError::Limit("memory")));
}

#[test]
fn endless_recursion_ends() {
    let text = "(module (func $f (export \"f\") (param i64 i64) (call $f (local.get 0) (local.get 1))))";
    for limits in [
        Limits { call_depth: 100, ..Limits::default() },
        Limits { stack_slots: 100, ..Limits::default() },
        Limits::default(),
    ] {
        let mut machine = started(text, "f", &[1, 2], limits);
        assert_eq!(machine.run(u64::MAX), Exit::Trapped(Trap::StackExhausted));
    }
}

#[test]
fn a_host_call_waits_for_its_result() {
    let text = "(module (import \"host\" \"add\" (func $add (param i32 i32) (result i32)))
        (func (export \"f\") (result i32) (i32.mul (call $add (i32.const 2) (i32.const 3)) (i32.const 10))))";
    let mut store = Store::new(Limits::default());
    let ty = FuncType { params: vec![ValType::I32; 2], results: vec![ValType::I32] };
    let add = store.add_host_func(&ty, 42);
    let instance = store.instantiate(&module(text), &[add]).unwrap();
    let Some(Extern::Func(func)) = store.export(instance, "f") else { panic!("no function") };
    let mut machine = Machine::new(store);
    machine.call(func, &[]).unwrap();
    let Exit::Host(call) = machine.run(u64::MAX) else { panic!("no host call") };
    assert_eq!((call.id, machine.host_arguments(2)), (42, &[2, 3][..]));
    let tick = machine.tick();
    assert_eq!(machine.run(u64::MAX), Exit::Host(call), "waits until the call is finished");
    machine.finish_host_call(&[5]);
    assert_eq!(machine.tick(), tick + 1);
    assert_eq!(machine.run(u64::MAX), Exit::Finished);
    assert_eq!(machine.results(1), [50]);
}

#[test]
fn a_refused_module_names_the_missing_feature() {
    let unsupported = [
        ("(module (func (drop (v128.const i64x2 0 0))))", "SIMD"),
        ("(module (memory 1) (memory 1))", "multi memory"),
        ("(module (memory i64 1))", "64-bit memory"),
        ("(module (func (return_call 0)))", "tail call"),
        ("(module (memory 1 1 shared))", "threads"),
        ("(module (tag))", "exceptions"),
    ];
    for (text, expected) in unsupported {
        match Module::new(&wat::parse_str(text).unwrap()) {
            Err(ModuleError::Unsupported { feature, .. }) => assert_eq!(feature, expected, "{text}"),
            other => panic!("{text}: {:?}", other.err()),
        }
    }
    let invalid = wat::parse_str("(module (func (result i32)))").unwrap();
    assert!(matches!(Module::new(&invalid), Err(ModuleError::Invalid { .. })));
}

#[test]
fn a_frame_has_at_most_65535_slots() {
    let locals = format!("(module (func {}))", "(local i64)".repeat(49_000));
    assert!(Module::new(&wat::parse_str(locals).unwrap()).is_ok());
    let operands = "(drop)".repeat(30_000);
    let text = format!(
        "(module (func {} {} {operands}))",
        "(local i64)".repeat(49_000),
        "(memory.size)".repeat(30_000)
    )
    .replace("(module", "(module (memory 1)");
    let error = Module::new(&wat::parse_str(text).unwrap()).unwrap_err();
    assert_eq!(error, ModuleError::FrameTooLarge { function: 0 });
}
