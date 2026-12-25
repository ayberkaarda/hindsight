//! Saved states from a hostile file.

#![allow(clippy::unwrap_used, clippy::panic, reason = "a test stops at the first surprise")]

use std::sync::Arc;

use hs_jit::Engine;
use hs_vm::{Exit, Extern, Limits, Machine, Module, State, Store};

const LIMITS: Limits = Limits { memory_pages: 4, table_entries: 20, stack_slots: 300, call_depth: 20 };

const TEXT: &str = r#"(module (memory 1 3) (table 2 8 funcref) (elem (i32.const 0) $f $f) (global (mut i32) (i32.const 3))
    (func $f (export "f") (param $n i32) (result i32) (local i64 i64 i64)
        (if (local.get $n) (then
            (drop (call_indirect (param i32) (result i32) (i32.sub (local.get $n) (i32.const 1)) (i32.const 1)))
            (drop (call $f (i32.shr_u (local.get $n) (i32.const 1))))))
        (table.set (i32.const 1) (table.get (i32.const 0)))
        (i32.store (i32.mul (local.get $n) (i32.const 4)) (global.get 0))
        (i32.add (local.get $n) (i32.const 1))))"#;

fn machine() -> Machine {
    let mut store = Store::new(LIMITS);
    let module = Arc::new(Module::new(&wat::parse_str(TEXT).unwrap()).unwrap());
    let instance = store.instantiate(&module, &[]).unwrap();
    let Some(Extern::Func(func)) = store.export(instance, "f") else { panic!("no function") };
    let mut machine = Machine::new(store);
    machine.call(func, &[12]).unwrap();
    machine
}

/// Whatever is accepted must run without a panic, and the same way in a used
/// and in a new machine, interpreted and compiled.
fn try_state(used: &mut Machine, engine: &mut Engine, state: &State) -> bool {
    let mut new = machine();
    let accepted = new.restore(state).is_ok();
    assert_eq!(used.restore(state).is_ok(), accepted);
    if accepted {
        let end = state.tick.saturating_add(400);
        let exits = [new.run(end), used.run(end)];
        assert_eq!(exits[0], exits[1]);
        assert_eq!(new.state(), used.state());
        used.restore(state).unwrap();
        assert_eq!(engine.run(used, end), exits[0]);
        assert_eq!(new.state(), used.state());
    }
    accepted
}

/// Frames at the same place would let a small file name any number of locals.
#[test]
fn frames_must_follow_from_the_calls() {
    let mut deep = machine();
    while deep.frames().len() < 4 {
        assert_eq!(deep.run(deep.tick() + 1), Exit::Limit);
    }
    let state = deep.state();
    assert!(machine().restore(&state).is_ok());
    for frame in 1..state.frames.len() {
        for change in [-1, 1] {
            let mut changed = state.clone();
            let base = &mut changed.frames[frame].return_base;
            *base = base.wrapping_add_signed(change);
            assert!(machine().restore(&changed).is_err(), "frame {frame} moved by {change}");
        }
    }
    let mut repeated = state.clone();
    repeated.frames.insert(1, repeated.frames[1]);
    assert!(machine().restore(&repeated).is_err());
}

#[test]
fn a_changed_state_is_refused_or_runs() {
    let mut used = machine();
    let mut engine = Engine::default();
    let (mut accepted, mut refused) = (0, 0);
    let mut tick = 0;
    let mut running = machine();
    while running.run(tick) == Exit::Limit {
        let state = running.state();
        assert!(try_state(&mut used, &mut engine, &state), "the state at tick {tick} is refused");
        let numbers = [0, 1, 2, 7, 100, 250, 299, 300, 301, 65_836, u32::MAX - 1, u32::MAX];
        for number in numbers {
            let mut changed: Vec<State> = vec![state.clone(); 12];
            changed[0].pc = number;
            changed[1].base = number;
            changed[2].instance = number;
            changed[3].outermost = Some(number);
            changed[4].stack.resize(number.min(70_000) as usize, 5);
            changed[5].stack.fill(number.into());
            changed[6].tables[0].resize(number.min(1_000) as usize, u64::from(number));
            changed[7].memory_pages[0] = number;
            changed[8].globals.resize(number.min(10) as usize, 0);
            changed[9].frames.truncate(number as usize);
            let last = changed[10].frames.len() - 1;
            changed[10].frames[last].return_base = number;
            changed[11].frames[last].return_pc = number;
            for state in &changed {
                if try_state(&mut used, &mut engine, state) { accepted += 1 } else { refused += 1 }
            }
        }
        tick += 7;
    }
    assert!(accepted > 1_000 && refused > 1_000, "{accepted} accepted, {refused} refused");
}
