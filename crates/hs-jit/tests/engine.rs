//! Changes between compiled code and the interpreter.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::sync::Arc;

use hs_jit::Engine;
use hs_vm::{Exit, Extern, Limits, Machine, Module, Store, Trap};

fn module(text: &str) -> Arc<Module> {
    Arc::new(Module::new(&wat::parse_str(text).unwrap()).unwrap())
}

fn started(module: &Arc<Module>, arguments: &[u64], limits: Limits) -> Machine {
    let mut store = Store::new(limits);
    let instance = store.instantiate(module, &[]).unwrap();
    let Some(Extern::Func(func)) = store.export(instance, "f") else { panic!("no function") };
    let mut machine = Machine::new(store);
    machine.call(func, arguments).unwrap();
    machine
}

const MIXED: &str = r#"(module (memory 1 4) (table 4 funcref) (elem (i32.const 0) $f $g)
    (global $sum (mut i64) (i64.const 0))
    (func $g (param i32) (result i32) (i32.div_s (i32.const 1000) (local.get 0)))
    (func $f (export "f") (param $n i32) (result i32) (local $i i32)
        (if (i32.eqz (local.get $n)) (then (return (i32.const 7))))
        (loop $next
            (i32.store offset=4094 (i32.mul (local.get $i) (i32.const 5)) (local.get $i))
            (global.set $sum (i64.add (global.get $sum) (i64.extend_i32_u (i32.load8_s (local.get $i)))))
            (br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 9))))
        (memory.copy (i32.const 4090) (i32.const 4080) (local.get $n))
        (drop (memory.grow (i32.const 1)))
        (block $a (block $b (br_table $a $b (local.get $n))) (global.set $sum (i64.const 1)))
        (i32.add (call_indirect (param i32) (result i32) (local.get $n) (i32.const 1))
                 (call $f (i32.sub (local.get $n) (i32.const 1))))))"#;

/// Every state on the way, with the written pages.
#[test]
fn a_run_stops_at_every_tick() {
    let module = module(MIXED);
    let mut engine = Engine::new(&module);
    let mut whole = started(&module, &[6], Limits::default());
    assert_eq!(engine.run(&mut whole, u64::MAX), Exit::Finished);
    assert_eq!(whole.results(1), [1000 / 6 + 200 + 250 + 333 + 500 + 1000 + 7]);
    let mut slow = started(&module, &[6], Limits::default());
    for tick in 0..whole.tick() {
        // From the start and from the state before
        let mut fast = started(&module, &[6], Limits::default());
        assert_eq!(engine.run(&mut fast, tick), Exit::Limit);
        assert_eq!(slow.run(tick), Exit::Limit);
        assert_eq!(fast.state(), slow.state(), "tick {tick}");
        let (fast_memory, slow_memory) = (fast.store.memory(0).unwrap(), slow.store.memory(0).unwrap());
        assert_eq!(fast_memory.bytes(), slow_memory.bytes(), "tick {tick}");
        assert!(fast_memory.written_pages().eq(slow_memory.written_pages()), "tick {tick}");
        assert_eq!(engine.run(&mut fast, tick + 1), slow.clone().run(tick + 1));
    }
}

#[test]
fn a_trap_is_the_same() {
    let module = module(MIXED);
    let limits = Limits { stack_slots: 60, ..Limits::default() };
    for (arguments, limits) in [([u64::from(u32::MAX)], Limits::default()), ([20], limits)] {
        let mut compiled = started(&module, &arguments, limits);
        let mut interpreted = started(&module, &arguments, limits);
        let exit = Engine::new(&module).run(&mut compiled, u64::MAX);
        assert!(matches!(exit, Exit::Trapped(_)));
        assert_eq!(exit, interpreted.run(u64::MAX));
        assert_eq!(compiled.state(), interpreted.state());
    }
}

#[test]
fn endless_recursion_ends() {
    let module = module(r#"(module (func $f (export "f") (call $f)))"#);
    for limits in [Limits { call_depth: 100, ..Limits::default() }, Limits::default()] {
        let mut machine = started(&module, &[], limits);
        assert_eq!(Engine::new(&module).run(&mut machine, u64::MAX), Exit::Trapped(Trap::StackExhausted));
        assert_eq!(machine.depth(), limits.call_depth as usize + 1);
    }
}

/// Machines on several threads compile and use the same functions.
#[test]
fn threads_share_the_code() {
    let functions: String = (0..200)
        .map(|index| {
            format!("(func $f{index} (param i32) (result i32) (i32.add (local.get 0) (i32.const {index})))")
        })
        .collect();
    let calls: String = (0..200).map(|index| format!("(call $f{index}")).rev().collect();
    let text = format!(
        "(module {functions} (func (export \"f\") (param i32) (result i32) {calls} (local.get 0){}))",
        ")".repeat(200)
    );
    let module = module(&text);
    for _ in 0..20 {
        let engine = Engine::new(&module);
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let (mut engine, module) = (engine.clone(), &module);
                scope.spawn(move || {
                    let mut machine = started(module, &[thread], Limits::default());
                    assert_eq!(engine.run(&mut machine, u64::MAX), Exit::Finished);
                    assert_eq!(machine.results(1), [thread + 199 * 200 / 2]);
                });
            }
        });
    }
}

/// The longest frame and a function that is too long for the compiler.
#[test]
fn extreme_functions() {
    let locals = "i64 ".repeat(49_990);
    let many = module(&format!(
        r#"(module (func (export "f") (param i32) (result i32) (local {locals})
            (local.set 49989 (i64.const 3)) (i32.add (local.get 0) (i32.wrap_i64 (local.get 49989)))))"#
    ));
    let body = "(local.set 0 (i32.xor (local.get 0) (i32.const 1)))".repeat(200_001);
    let long = module(&format!(
        r#"(module (func $long (param i32) (result i32) {body} (local.get 0))
            (func (export "f") (param i32) (result i32) (call $long (local.get 0))))"#
    ));
    for (module, result) in [(many, 8), (long, 4)] {
        let mut engine = Engine::new(&module);
        for _ in 0..2 {
            let mut machine = started(&module, &[5], Limits::default());
            assert_eq!(engine.run(&mut machine, u64::MAX), Exit::Finished);
            assert_eq!(machine.results(1), [result]);
        }
    }
}
