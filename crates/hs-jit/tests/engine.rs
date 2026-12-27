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

/// The value can be in a register for numbers, in one for floats, or only in
/// its slot.
#[test]
fn a_local_that_is_written_to_itself() {
    let module = module(
        r#"(module (memory 1) (func (export "f") (param $n i32) (result i32) (local $f f32) (local $d f64) (local $l i64)
        (local.set $n (local.get $n))
        (loop $next
            (local.set $f (f32.add (local.get $f) (f32.const 1.5)))
            (local.set $f (local.get $f))
            (local.set $d (f64.sub (local.get $d) (f64.const 2.5)))
            (f64.store (i32.const 8) (local.tee $d (local.get $d)))
            (local.set $d (local.get $d))
            (local.set $l (i64.sub (local.get $l) (i64.const 1)))
            (local.set $l (local.tee $l (local.get $l)))
            (local.set $f (local.get $f))
            (br_if $next (local.tee $n (i32.sub (local.get $n) (i32.const 1)))))
        (i32.sub (i32.trunc_f32_s (local.get $f)) (i32.wrap_i64 (local.get $l)))))"#,
    );
    let mut engine = Engine::new(&module);
    let mut slow = started(&module, &[4], Limits::default());
    let mut tick = 0;
    loop {
        let mut fast = started(&module, &[4], Limits::default());
        let exit = slow.run(tick);
        assert_eq!(engine.run(&mut fast, tick), exit, "tick {tick}");
        assert_eq!(fast.state(), slow.state(), "tick {tick}");
        if exit == Exit::Finished {
            break;
        }
        tick += 1;
    }
    // 2 before the loop, 15 in each round, 4 after it
    assert_eq!((slow.results(1), slow.tick()), (&[10][..], 2 + 4 * 15 + 4));
    assert!(engine.compiled() > 0 || !Engine::is_supported());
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

/// Without this, every other test could compare the interpreter with itself.
#[test]
#[cfg(target_arch = "x86_64")]
fn functions_are_compiled() {
    assert!(Engine::is_supported(), "this processor is too old for the tests of the compiler");
    let module = module(MIXED);
    let mut engine = Engine::new(&module);
    assert_eq!(engine.compiled(), 0);
    assert_eq!(engine.run(&mut started(&module, &[6], Limits::default()), u64::MAX), Exit::Finished);
    assert_eq!(engine.compiled(), 2);
}

/// Runs with both engines and compares everything at the end.
fn same(module: &Arc<Module>, arguments: &[u64]) -> Exit {
    let mut compiled = started(module, arguments, Limits::default());
    let mut interpreted = compiled.clone();
    let mut engine = Engine::new(module);
    let exit = engine.run(&mut compiled, u64::MAX);
    assert!(engine.compiled() > 0 || !Engine::is_supported());
    assert_eq!(exit, interpreted.run(u64::MAX), "{arguments:?}");
    assert_eq!(compiled.state(), interpreted.state(), "{arguments:?}");
    if let (Some(one), Some(other)) = (compiled.store.memory(0), interpreted.store.memory(0)) {
        assert!(one.bytes() == other.bytes(), "{arguments:?}");
        assert!(one.written_pages().eq(other.written_pages()), "{arguments:?}");
    }
    exit
}

#[test]
fn copies_mark_each_page() {
    let module = module(
        r#"(module (memory 1) (func (export "f") (param i32 i32 i32 i32)
            (if (local.get 3)
                (then (memory.copy (local.get 0) (local.get 1) (local.get 2)))
                (else (memory.fill (local.get 0) (local.get 1) (local.get 2))))))"#,
    );
    for target in [0, 1, 4095, 4096, 8000, 65_535, 65_536, 65_537, u64::from(u32::MAX)] {
        for source in [0, 100, 4000, 20_000, 61_440, 65_536, u64::from(u32::MAX)] {
            for length in [0, 1, 2, 96, 97, 193, 4095, 4096, 4097, 9000, u64::from(u32::MAX)] {
                same(&module, &[target, source, length, 0]);
                same(&module, &[target, source, length, 1]);
            }
        }
    }
}

#[test]
fn division_at_the_borders() {
    for (ty, borders) in [
        ("i32", [0, 1, 2, 7, 0x7fff_ffff, 0x8000_0000, 0x8000_0001, 0xffff_ffff]),
        ("i64", [0, 1, 2, 7, u64::MAX >> 1, 1 << 63, (1 << 63) + 1, u64::MAX]),
    ] {
        for name in ["div_s", "rem_s", "div_u", "rem_u"] {
            let text = |right: &str| {
                module(&format!(
                    r#"(module (func (export "f") (param {ty} {ty}) (result {ty}) ({ty}.{name} (local.get 0) {right})))"#
                ))
            };
            let (slots, minus_one, zero) =
                (text("(local.get 1)"), text(&format!("({ty}.const -1)")), text(&format!("({ty}.const 0)")));
            for left in borders {
                for right in borders {
                    let exit = same(&slots, &[left, right]);
                    assert_eq!(right == 0, exit == Exit::Trapped(Trap::DivisionByZero));
                }
                same(&minus_one, &[left, 1]);
                same(&zero, &[left, 1]);
            }
        }
    }
}

#[test]
fn tables_and_references() {
    let module = module(
        r#"(module (table 3 funcref) (table 7 externref) (elem (i32.const 1) $f)
            (func $f (export "f") (param $index i32) (result i32 i32 funcref funcref)
                (table.size 0) (table.size 1) (ref.func $f) (table.get 0 (local.get $index))))"#,
    );
    for index in [0, 1, 2, 3, u64::from(u32::MAX)] {
        let exit = same(&module, &[index]);
        assert_eq!(exit, if index < 3 { Exit::Finished } else { Exit::Trapped(Trap::TableOutOfBounds) });
    }
}

/// Few instructions can need much code. That would take long, and nothing could
/// interrupt it.
#[test]
fn code_has_a_limit() {
    let calls = "(call_indirect (i32.const 0))".repeat(90_000);
    let module = module(&format!(
        r#"(module (table 1 funcref) (func (export "f") (call $long)) (func $long {calls}))"#
    ));
    let mut engine = Engine::new(&module);
    let mut machine = started(&module, &[], Limits::default());
    assert!(matches!(engine.run(&mut machine, u64::MAX), Exit::Trapped(_)));
    assert!(engine.compiled() < 2);
}

/// The largest depth in parts of a run, compared with a look at every tick.
#[test]
fn the_deepest_call() {
    let text = r#"(module (func $f (export "f") (param $n i32) (local $i i32)
        (if (i32.eqz (local.get $n)) (then (return)))
        (loop $next
            (call $f (i32.shr_u (i32.mul (local.get $n) (local.get $i)) (i32.const 2)))
            (br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (i32.const 4))))))"#;
    let module = module(text);
    let mut engine = Engine::new(&module);
    for part in [1, 2, 7, 50, 333, 100_000] {
        let mut fast = started(&module, &[11], Limits::default());
        let mut slow = fast.clone();
        let mut depths = Vec::new();
        loop {
            let (end, mut found, mut expected) = (fast.tick() + part, 0, slow.depth());
            let exit = engine.run_deepest(&mut fast, end, &mut found);
            for tick in slow.tick() + 1..=end {
                let done = slow.run(tick) != Exit::Limit;
                expected = expected.max(slow.depth());
                if done {
                    break;
                }
            }
            assert_eq!(fast.state(), slow.state());
            assert_eq!(found, expected, "up to tick {end} in parts of {part}");
            depths.push(found);
            if exit != Exit::Limit {
                break;
            }
        }
        assert!(depths.iter().max() > Some(&3));
    }
}
